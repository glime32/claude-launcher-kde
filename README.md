<p align="center"><img src="docs/banner-claude-launcher-kde.png" alt="claude-launcher-kde" width="100%"></p>

<p align="center"><img src="https://img.shields.io/badge/platform-KDE%20Plasma%206-1d99f3?style=flat-square" alt="platform"> <img src="https://img.shields.io/badge/Rust%20·%20fzf-000000?style=flat-square" alt="Rust fzf"> <img src="https://img.shields.io/badge/license-MIT-610089?style=flat-square" alt="license"></p>

<p align="center"><a href="README.fr.md">🇫🇷 Version française</a></p>

**Type "claude" in the KDE app launcher (or press Meta+C): a window opens with all your Claude Code conversations, most recent first. Pick one to resume it, or type a title to start a new one. Every window gets its own color, so you never mix them up.**

<p align="center"><img src="docs/fenetres.png" width="100%" alt="the menu and a Claude window"></p>

## The menu

- **Every conversation** from every folder, with title, date, folder and a preview of the first and last message. Conversations older than 7 days are greyed out.
- **Enter** resumes it in the right folder. If it is already open in another window (● in its color), that window is raised instead of opening a second one.
- **Ctrl-N**, or a search that matches nothing, starts a new one: you give a title, then a folder (Tab completes, the last 6 folders are offered by number, a missing folder can be created).
- **Ctrl-F** searches the message text (accent- and case-insensitive), **Ctrl-T** goes back to titles, **Ctrl-E** pins a conversation at the top (📌).
- The menu opens in 2 ms: a per-conversation index lives in `~/.cache/claude-launcher/` and only the new tail of changed files is read.

## The windows

- **One color per window** (22 colors). Tab bar, frame, cursor and the Claude Code theme all use it, and a conversation keeps its color from one session to the next. Inactive windows are dimmed. Once they're all taken, more windows still open (up to 50 more): they're called contour-1, contour-2…, with a bright violet dashed frame and their number at the left of the bar.
- **The tab bar shows the conversation title** and follows it live (Claude's automatic title, or `/rename`), after a state icon: ⏳ Claude is working, ✓ your turn, ❗ Claude waits for your approval.
- **Short titles**: when Claude Code doesn't give one, Haiku is asked for a 2–3 word title in the background, plus a subtitle shown in the menu preview. Your own titles always win.
- **A check box** at the end of the bar (☐ → ☑) to mark a conversation; it stays checked when the window reopens. It's drawn by a small Konsole plugin.
- **A notification when Claude is done** or needs a permission, only if you aren't already looking at that window; its "Afficher" button brings it back. With the screen locked it also goes to your phone through [ntfy](https://ntfy.sh), if a topic is set in `~/.config/claude-usage/config.json` (shared with [claude-usage-plasma](https://github.com/glime32/claude-usage-plasma), which also shows one dot per open window).
- **Claude windows in the middle of the taskbar**, in the "Fenêtres Claude" widget: it only shows the ones working, waiting for your approval, or done with a question. A 4-dot button opens the list of all of them, sorted by urgency, where you search by typing (title or color, ignoring accents and case). Each tile is a rounded square in the window's color with the Claude Code mascot on it, drawn on whole pixels so it stays sharp at 32 px.
- **Back after a crash or a shutdown**: at the next login, every window that a crash, a logout or a shutdown closed reopens on the same conversation, in the same color, in its place on its desktop, with its last state and the text you hadn't sent yet (Claude doesn't carry on by itself). A window you close yourself, or where you quit Claude, is forgotten.
- **Ctrl+Z undoes your typing** like in a text editor (Konsole key table `claude.keytab`) instead of suspending Claude. New windows open in a free quarter of the screen.

Windows have no KDE title bar: move them with **Meta + drag**, resize with **Meta + right-drag**.

## Install

**Download:** [latest release](https://github.com/glime32/claude-launcher-kde/releases/latest), built for Linux x86-64.

Needs KDE Plasma 6, Konsole, fzf, Rust (`cargo`) and [Claude Code](https://claude.com/claude-code). For the check box: g++ and Qt 6 development files (optional).

```bash
git clone https://github.com/glime32/claude-launcher-kde && cd claude-launcher-kde && ./install.sh
```

Then search **Claude Code** in the app launcher, or press Meta+C. To change the colors, edit `~/.config/claude-window/couleurs` (`name r,g,b`) and run `./install.sh` again.

## How it works

Everything is Rust (version 0.1 was bash and Python): a small shared library and eight binaries installed in `~/.local/bin`.

| Binary | Role |
|---|---|
| `claude-window` | Takes a free color (lock + pid file per color in `$XDG_RUNTIME_DIR/claude-couleurs/`) and opens Konsole with that color's Qt stylesheet and settings. At login, `claude-window --reprise` (from `~/.config/autostart/`) reopens the windows recorded in `~/.local/state/claude-window/fenetres/`. |
| `claude-launcher` | Shows the fzf menu, then runs Claude in its own process group as the terminal's foreground group, and supervises it. |
| `claude-menu` | Keeps the conversation index and feeds the menu its rows, preview and search. |
| `claude-hook` | Claude Code hook (passed through `--settings`, only in these windows): writes the state, keeps a synced copy on disk for the reopening, and sends notifications. It never prints anything, or Claude would add it to the conversation. |
| `claude-focus` | Raises a window by pid (small KWin script). |
| `claude-couleurs` | Generates, for each color, the Konsole stylesheet, the Claude Code theme (`~/.claude/themes/`), the icons, a hidden `.desktop` and a KWin rule without decoration. |
| `claude-titre` | Asks Haiku for a short title and a subtitle for a conversation (once, in the background). |
| `claude-editeur` | Ctrl+G editor: opens Kate, and a pasted image becomes a file in `~/claude/images/` that Claude can read. |

A few KDE quirks handled on the way:

- fzf runs in its own pseudo-terminal with the "synchronized update" sequences stripped: otherwise Konsole sometimes froze the window blank;
- the launcher writes the window title itself, not Claude;
- Plasma 6.8's taskbar files every window whose executable is named `konsole` under Konsole, whatever its app id. So `claude-window` runs a copy of Konsole named `claude-konsole` (in `~/.cache/claude-launcher/`, refreshed when Konsole is updated), and each window gets its own `.desktop` and icon back;
- a window closed by hand and a window closed by a logout both just get SIGHUP. The launcher asks ksmserver (`isShuttingDown`) and systemd (`stopping`) which one it was, and keeps the record only for the second;
- Plasma never closes a notification that went into its history, so `notify-send -w` would wait for hours. The hook gives up after 2 minutes: the notification stays, its "Afficher" button stops working.

## Tests

```bash
cargo build --release && python3 tools/test-reprise.py
```

13 reopening checks (crash, logout, window closed by hand, deleted conversation, window still open…) in a throwaway home, with fake `claude`, KDE and Konsole. A few seconds.

## Uninstall

```bash
./uninstall.sh
```

Your conversations are not touched. The automatic reopening is removed as well.
