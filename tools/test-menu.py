#!/usr/bin/env python3
"""Ctrl-R (rename) and Ctrl-D (trash) in the menu, with the real launcher and fzf in a
throwaway home; fzf's state is read through --listen.

    python3 tools/test-menu.py [work dir]      (built binaries in target/release)
"""
import fcntl, json, os, pty, select, signal, struct, subprocess, sys, tempfile, termios, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target/release")
T = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp(prefix="test-menu-")
HOME, RUN = f"{T}/home", f"{T}/run"
PROJ = f"{HOME}/.claude/projects/-test"
SOCK = f"{T}/fzf.sock"
A, B, C = (f"{d * 8}-{d * 4}-4{d * 3}-8{d * 3}-{d * 12}" for d in "abc")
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


def conversation(sid, first, extra, age):
    lines = [{"type": "user", "message": {"role": "user", "content": first}, "cwd": HOME, "sessionId": sid},
             {"type": "assistant", "message": {"role": "assistant", "content": [{"type": "text", "text": "ok"}]}, "cwd": HOME}]
    lines += extra
    path = f"{PROJ}/{sid}.jsonl"
    write(path, "".join(json.dumps(l) + "\n" for l in lines))
    t = time.time() - age
    os.utime(path, (t, t))


def setup():
    subprocess.run(["rm", "-rf", T])
    os.makedirs(f"{HOME}/.local/bin")
    for b in ("claude-menu", "claude-launcher", "claude-focus", "claude-window"):
        os.symlink(f"{BIN}/{b}", f"{HOME}/.local/bin/{b}")
    write(f"{HOME}/.config/claude-window/couleurs", "essai1 34,197,94\nessai2 59,130,246\n")
    conversation(A, "Premier message alpha", [{"type": "ai-title", "aiTitle": "Titre alpha", "sessionId": A}], 1000)
    conversation(B, "Premier message bravo", [{"type": "custom-title", "customTitle": "Titre bravo", "sessionId": B}], 2000)
    conversation(C, "Message charlie", [], 3000)
    write(f"{PROJ}/{A}/subagents/agent.jsonl", "{}\n")
    write(f"{T}/fake/kdialog", f"#!/bin/bash\necho \"$*\" > {T}/kdialog.txt\necho 'Nom depuis la barre'\n", 0o755)
    write(f"{T}/fake/konsole", f"#!/bin/bash\necho \"$CLAUDE_FRAME_COLOR $CLAUDE_NEW_DIR\" > {T}/konsole.txt\n", 0o755)
    write(f"{T}/fake/claude", f"#!/bin/bash\npwd > {T}/claude.txt\nprintf '%s\\n' \"$@\" >> {T}/claude.txt\nsleep ${{PAUSE_ESSAI:-0}}\n", 0o755)
    os.makedirs(f"{HOME}/projet")
    write(f"{T}/fake/gio", f"""#!/bin/bash
echo "$*" >> {T}/gio.txt
mkdir -p {T}/corbeille
shift 2; mv -- "$@" {T}/corbeille/
""", 0o755)


def env():
    return {"HOME": HOME, "XDG_RUNTIME_DIR": RUN, "XDG_STATE_HOME": f"{T}/state", "XDG_CACHE_HOME": f"{T}/cache",
            "PATH": f"{T}/fake:/usr/bin:/bin", "TERM": "xterm-256color", "CLAUDE_FRAME_COLOR": "essai1",
            "CLAUDE_FRAME_RGB": "34,197,94", "FZF_DEFAULT_OPTS": f"--listen={SOCK}"}


class Menu:
    def __init__(self):
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 160, 0, 0))
            os.execve(f"{BIN}/claude-launcher", ["claude-launcher"], env())
        self.screen = b""
        self.pump(2.5)

    def pump(self, secs):
        end = time.time() + secs
        while time.time() < end:
            r, _, _ = select.select([self.fd], [], [], 0.05)
            if r:
                try:
                    data = os.read(self.fd, 65536)
                except OSError:
                    return
                self.screen += data
                if b"\x1b[6n" in data:
                    os.write(self.fd, b"\x1b[1;1R")

    def keys(self, *seq, wait=0.6):
        for k in seq:
            os.write(self.fd, k.encode() if isinstance(k, str) else k)
            self.pump(0.25)
        self.pump(wait)

    def shown(self, text):
        """Appeared on screen since the last call."""
        out = self.screen.decode(errors="replace")
        self.screen = b""
        return text in out

    def state(self):
        r = subprocess.run(["curl", "-s", "--unix-socket", SOCK, "http://fzf?limit=50"], capture_output=True, text=True)
        try:
            return json.loads(r.stdout)
        except ValueError:
            return {}

    def current(self):
        return (self.state().get("current") or {}).get("text", "")

    def goto(self, sid):
        for _ in range(6):
            if sid in self.current():
                return True
            self.keys("\x1b[B", wait=0.3)
        return sid in self.current()

    def rows(self):
        return [m.get("text", "") for m in self.state().get("matches", [])]

    def close(self):
        try:
            os.kill(self.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        os.waitpid(self.pid, 0)


def custom_titles(sid):
    out = []
    for line in open(f"{PROJ}/{sid}.jsonl"):
        rec = json.loads(line)
        if rec.get("type") == "custom-title":
            out.append(rec["customTitle"])
    return out


setup()
window = subprocess.Popen(["bash", "-c", "sleep 60; true", "claude-code-essai2"])  # B is open in a window
write(f"{RUN}/claude-couleurs/essai2", str(window.pid))
write(f"{RUN}/claude-couleurs/essai2.session", B)
m = Menu()
try:
    rows = m.rows()
    report("menu affiché", len(rows) == 4 and A in rows[1], f"{len(rows)} lignes")
    m.keys("\x1b[B")
    report("curseur sur alpha", A in m.current())

    mtime = os.stat(f"{PROJ}/{A}.jsonl").st_mtime
    m.keys("\x12")
    st = m.state()
    report("Ctrl-R : le titre actuel est prérempli", st.get("query") == "Titre alpha", repr(st.get("query")))
    if os.environ.get("ECRAN"):
        print(repr(m.screen[-3000:]))
    report("Ctrl-R : l'aide s'affiche en bas", m.shown("Entrée : enregistrer le nouveau nom"))
    m.keys("\x15", "Nouveau (nom) ~ é", "\r", wait=1.0)
    report("Entrée : le nom est enregistré comme /rename", custom_titles(A) == ["Nouveau (nom) ~ é"], str(custom_titles(A)))
    report("la date de la conversation n'a pas changé", abs(os.stat(f"{PROJ}/{A}.jsonl").st_mtime - mtime) < 0.01)
    st = m.state()
    report("retour à la recherche, requête vide", st.get("query") == "", repr(st.get("query")))
    report("le curseur reste sur la conversation renommée", A in m.current() and "Nouveau (nom) ~ é" in m.current(), m.current()[:90])

    m.keys("\x12", "\x15", "abandon", "\x1b", wait=1.0)
    report("Échap annule le renommage", custom_titles(A) == ["Nouveau (nom) ~ é"] and m.state().get("query") == "")
    report("le menu est toujours là après Échap", A in m.current())

    m.keys("nouv", wait=0.8)
    m.keys("\x12", "\x15", "Titre final", "\r", wait=1.0)
    report("renommer pendant une recherche garde la recherche", m.state().get("query") == "nouv", repr(m.state().get("query")))
    m.keys("\x15", wait=0.8)

    m.keys("\x1b[A", "\x1b[A", "\x1b[A")
    report("curseur sur bravo (ouverte)", m.goto(B))
    m.shown("")
    m.keys("\x04")
    report("Ctrl-D sur une conversation ouverte : refus", m.shown("ferme d'abord sa fenêtre") and not os.path.exists(f"{T}/gio.txt"))
    m.keys("\x04")
    report("… même deux fois", os.path.exists(f"{PROJ}/{B}.jsonl"))

    m.keys("\x1b[A", "\x1b[A", "\x1b[A")
    report("curseur sur alpha", m.goto(A))
    m.shown("")
    m.keys("\x04")
    report("premier Ctrl-D : demande de confirmation", m.shown("Ctrl-D encore pour supprimer") and os.path.exists(f"{PROJ}/{A}.jsonl"))
    m.keys("\x1b[B", "\x1b[A")
    report("bouger annule la demande", not os.path.exists(f"{RUN}/claude-couleurs/essai1.menu"))
    m.keys("\x04")
    report("Ctrl-D après avoir bougé redemande", os.path.exists(f"{PROJ}/{A}.jsonl"))
    m.shown("")
    m.keys("\x04", wait=1.0)
    trashed = open(f"{T}/gio.txt").read() if os.path.exists(f"{T}/gio.txt") else ""
    report("deuxième Ctrl-D : à la corbeille, avec son dossier",
           f"{A}.jsonl" in trashed and trashed.rstrip().endswith(f"{PROJ}/{A}") and not os.path.exists(f"{PROJ}/{A}.jsonl"), trashed.strip())
    report("message de corbeille", m.shown("est dans la corbeille"))
    rows = m.rows()
    report("la conversation a quitté la liste", len(rows) == 3 and not any(A in r for r in rows), f"{len(rows)} lignes")
    report("plus d'index pour elle", not any(f.startswith(A) for f in os.listdir(f"{T}/cache/claude-launcher/index")))

    m.keys("\x06", "charlie", wait=1.0)
    report("Ctrl-F : recherche dans les messages", len(m.rows()) == 1 and C in m.current(), f"{len(m.rows())} lignes")
    m.keys("\x12", "\x15", "Nom charlie", "\r", wait=1.0)
    st = m.state()
    report("renommer depuis les messages y revient avec la recherche",
           custom_titles(C) == ["Nom charlie"] and st.get("query") == "charlie" and C in m.current() and "Nom charlie" in m.current(),
           f"{st.get('query')!r} {m.current()[:80]!r}")
    m.keys("\x14", wait=0.8)

    m.keys("\x1b", wait=1.0)
    p, _ = os.waitpid(m.pid, os.WNOHANG)
    report("Échap quitte le menu", p == m.pid)
    if p == m.pid:
        m.pid = None
finally:
    if m.pid:
        m.close()
    window.kill()
    window.wait()

# right-click menu of a tile (claude-focus), B being open in window essai2
window = subprocess.Popen(["bash", "-c", "sleep 60; true", "claude-code-essai2"])
write(f"{RUN}/claude-couleurs/essai2", str(window.pid))
write(f"{RUN}/claude-couleurs/essai2.titre", "Titre bravo")


def focus(*args):
    return subprocess.run([f"{BIN}/claude-focus", *map(str, args)], env=env(), capture_output=True).returncode


def published():
    return {w["couleur"]: w for w in json.load(open(f"{RUN}/claude-couleurs/fenetres.json"))}


try:
    focus("--publier")
    w = published().get("essai2", {})
    report("la barre connaît la conversation de la fenêtre", w.get("session") == B and w.get("epingle") is False, str(w)[:120])
    code = focus("--renommer", window.pid)
    asked = open(f"{T}/kdialog.txt").read() if os.path.exists(f"{T}/kdialog.txt") else ""
    report("Renommer : la boîte montre le titre actuel", "--inputbox" in asked and asked.strip().endswith("Titre bravo"), asked.strip())
    report("Renommer : enregistré comme /rename", code == 0 and custom_titles(B)[-1] == "Nom depuis la barre", str(custom_titles(B)))
    focus("--epingler", window.pid)
    report("Épingler : épinglée et la barre le sait", published()["essai2"]["epingle"] is True)
    focus("--epingler", window.pid)
    report("Désépingler", published()["essai2"]["epingle"] is False)
    report("rien à faire sans fenêtre", focus("--epingler", 999999) == 1 and focus("--renommer", 999999) == 1)

    checks = lambda: json.load(open(f"{T}/state/claude-window/coches.json"))
    mark = f"{RUN}/claude-couleurs/essai2.coche"
    focus("--cocher", window.pid)
    report("Cocher : retenu pour la conversation, case ☑ et coin de la tuile",
           checks() == [B] and os.path.exists(mark) and published()["essai2"]["coche"] is True)
    focus("--cocher", window.pid)
    report("Décocher", checks() == [] and not os.path.exists(mark) and published()["essai2"]["coche"] is False)
    focus("--cocher", window.pid)
    report("cocher sans fenêtre ne fait rien", focus("--cocher", 999999) == 1 and checks() == [B])
finally:
    window.kill()
    window.wait()

# new conversation in a given folder: claude-window passes it, the launcher skips menu and folder question
subprocess.run([f"{BIN}/claude-window", "--dossier", f"{HOME}/projet"], env=env(), capture_output=True, timeout=10)
k = open(f"{T}/konsole.txt").read().split() if os.path.exists(f"{T}/konsole.txt") else []
report("claude-window --dossier transmet le dossier", k[1:] == [f"{HOME}/projet"], " ".join(k))
pid, fd = pty.fork()
if pid == 0:
    fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 160, 0, 0))
    os.execve(f"{BIN}/claude-launcher", ["claude-launcher"], {**env(), "CLAUDE_NEW_DIR": f"{HOME}/projet"})
seen, end, sent = b"", time.time() + 8, False
while time.time() < end:
    r, _, _ = select.select([fd], [], [], 0.05)
    if r:
        try:
            data = os.read(fd, 65536)
        except OSError:
            break
        seen += data
        if b"\x1b[6n" in data:
            os.write(fd, b"\x1b[1;1R")
    if not sent and b"Titre" in seen:
        time.sleep(0.3)
        os.write(fd, b"Dans le projet\r")
        sent = True
    if os.waitpid(pid, os.WNOHANG)[0]:
        pid = None
        break
if pid:
    os.kill(pid, signal.SIGKILL)
    os.waitpid(pid, 0)
ran = open(f"{T}/claude.txt").read().split("\n") if os.path.exists(f"{T}/claude.txt") else []
report("nouvelle conversation dans le dossier, sans menu ni question de dossier",
       ran[:1] == [f"{HOME}/projet"] and "Dans le projet" in ran and b"Dossier :" in seen and b"Rechercher" not in seen, " | ".join(ran[:6]))

# a checked conversation reopened in another window is still checked
mark = f"{RUN}/claude-couleurs/essai1.coche"
pid, fd = pty.fork()
if pid == 0:
    fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 160, 0, 0))
    os.execve(f"{BIN}/claude-launcher", ["claude-launcher"], {**env(), "CLAUDE_RESUME_SID": B, "PAUSE_ESSAI": "2"})
seen_mark, end = False, time.time() + 8
while time.time() < end:
    r, _, _ = select.select([fd], [], [], 0.05)
    if r:
        try:
            os.read(fd, 65536)
        except OSError:
            pass
    seen_mark |= os.path.exists(mark)
    if os.waitpid(pid, os.WNOHANG)[0]:
        pid = None
        break
if pid:
    os.kill(pid, signal.SIGKILL)
    os.waitpid(pid, 0)
report("rouverte ailleurs, la conversation cochée l'est toujours", seen_mark)
report("la fenêtre fermée, sa case disparaît", not os.path.exists(mark))

left = [l for l in subprocess.run(["pgrep", "-af", T], capture_output=True, text=True).stdout.splitlines() if "test-menu.py" not in l]
report("aucun processus restant", not left, "; ".join(left))
print(f"\n{failures} échec(s)" if failures else "\nTout est bon.")
sys.exit(1 if failures else 0)
