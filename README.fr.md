<p align="center"><img src="docs/banner-claude-launcher-kde.png" alt="claude-launcher-kde" width="100%"></p>

<p align="center"><img src="https://img.shields.io/badge/platform-KDE%20Plasma%206-1d99f3?style=flat-square" alt="platform"> <img src="https://img.shields.io/badge/Rust%20·%20fzf-000000?style=flat-square" alt="Rust fzf"> <img src="https://img.shields.io/badge/license-MIT-610089?style=flat-square" alt="license"></p>

<p align="center"><a href="README.md">🇬🇧 English version</a></p>

**Tape « claude » dans le lanceur d'applications KDE (ou Meta+C) : une fenêtre s'ouvre avec toutes tes conversations Claude Code, les plus récentes en haut. Choisis-en une pour la reprendre, ou tape un titre pour en commencer une nouvelle. Chaque fenêtre a sa propre couleur : impossible de les confondre.**

<p align="center"><img src="docs/fenetres.png" width="100%" alt="le menu et une fenêtre Claude"></p>

## Le menu

- **Toutes les conversations** de tous les dossiers, avec titre, date, dossier, et un aperçu du premier et du dernier message. Les conversations de plus de 7 jours sont en gris.
- **Entrée** reprend la conversation dans le bon dossier. Si elle est déjà ouverte dans une autre fenêtre (● de sa couleur), cette fenêtre passe au premier plan au lieu d'en ouvrir une deuxième.
- **Ctrl-N**, ou une recherche qui ne correspond à rien, en commence une nouvelle : tu donnes un titre, puis un dossier (Tab complète, les 6 derniers dossiers sont proposés par numéro, un dossier qui n'existe pas peut être créé).
- **Ctrl-F** cherche dans le texte des messages (sans tenir compte des accents ni des majuscules), **Ctrl-T** revient aux titres, **Ctrl-E** épingle une conversation en haut de la liste (📌).
- Le menu s'ouvre en 2 ms : un index par conversation est tenu à jour dans `~/.cache/claude-launcher/` et seule la fin des fichiers modifiés est relue.

## Les fenêtres

- **Une couleur par fenêtre** (22 couleurs). La barre d'onglet, le cadre, le curseur et le thème de Claude Code prennent cette couleur, et une conversation garde la sienne d'une fois sur l'autre. Les fenêtres inactives sont atténuées. Quand toutes sont prises, les suivantes s'ouvrent quand même (jusqu'à 50 de plus) : elles s'appellent contour-1, contour-2…, ont un cadre en tirets violet vif et leur numéro à gauche de la barre.
- **La barre affiche le titre de la conversation** et le suit en direct (titre automatique de Claude, ou `/rename`), précédé de l'état : ⏳ Claude travaille, ✓ à toi, ❗ Claude attend ton accord.
- **Des titres courts** : quand Claude Code n'en donne pas, un titre de 2 ou 3 mots est demandé à Haiku en arrière-plan, plus un sous-titre affiché dans l'aperçu du menu. Tes propres titres gagnent toujours.
- **Une case à cocher** au bout de la barre (☐ → ☑) pour marquer une conversation ; elle reste cochée quand la fenêtre se rouvre. Elle est dessinée par un petit greffon Konsole.
- **Notification quand Claude a fini** ou attend une permission, seulement si tu ne regardes pas déjà cette fenêtre. Son bouton « Afficher » la ramène. Écran verrouillé : la notification part aussi sur ton téléphone avec [ntfy](https://ntfy.sh), si un topic est réglé dans `~/.config/claude-usage/config.json` (le même que [claude-usage-plasma](https://github.com/glime32/claude-usage-plasma), qui montre aussi une pastille par fenêtre ouverte).
- **Les fenêtres Claude au milieu de la barre des tâches**, dans le widget « Fenêtres Claude » : il ne montre que celles qui travaillent, qui attendent ton accord ou qui ont fini sur une question. Un bouton à 4 points ouvre la liste de toutes, triée par urgence, où tu cherches en tapant (titre ou couleur, sans accents ni majuscules). Chaque tuile est un carré arrondi à la couleur de la fenêtre, avec la mascotte de Claude Code dessus, dessinée sur des pixels entiers pour rester nette en 32 px.
- **De retour après un plantage ou un arrêt** : à l'ouverture de session suivante, chaque fenêtre fermée par un plantage, une déconnexion ou un arrêt se rouvre sur la même conversation, dans la même couleur, à sa place sur son bureau, avec son dernier état et le texte que tu n'avais pas encore envoyé (Claude ne repart pas tout seul). Une fenêtre que tu fermes toi-même, ou dont tu quittes Claude, est oubliée.
- **Ctrl+Z annule ce que tu tapes**, comme dans un éditeur de texte (table de touches Konsole `claude.keytab`), au lieu de suspendre Claude. Les fenêtres neuves s'ouvrent dans un quart d'écran libre.

Les fenêtres n'ont pas de barre de titre KDE : déplace-les avec **Meta + glisser**, redimensionne avec **Meta + clic droit glissé**.

## Installation

**Télécharger :** [dernière version](https://github.com/glime32/claude-launcher-kde/releases/latest), déjà compilé pour Linux x86-64.

Il faut KDE Plasma 6, Konsole, fzf, Rust (`cargo`) et [Claude Code](https://claude.com/claude-code). Pour la case à cocher : g++ et Qt 6 de développement (facultatif).

```bash
git clone https://github.com/glime32/claude-launcher-kde && cd claude-launcher-kde && ./install.sh
```

Ensuite, cherche **Claude Code** dans le lanceur d'applications, ou Meta+C. Pour changer les couleurs : `~/.config/claude-window/couleurs` (`nom r,g,b`), puis relance `./install.sh`.

## Comment ça marche

Tout est en Rust (la version 0.1 était en bash et Python) : une petite bibliothèque commune et huit binaires installés dans `~/.local/bin`.

| Binaire | Rôle |
|---|---|
| `claude-window` | Prend une couleur libre (verrou + fichier pid par couleur dans `$XDG_RUNTIME_DIR/claude-couleurs/`), ouvre Konsole avec la feuille de style Qt et les réglages de cette couleur. À l'ouverture de session, `claude-window --reprise` (lancé depuis `~/.config/autostart/`) rouvre les fenêtres notées dans `~/.local/state/claude-window/fenetres/`. |
| `claude-launcher` | Affiche le menu fzf, puis lance Claude dans son propre groupe de processus, au premier plan du terminal, et le surveille. |
| `claude-menu` | Tient l'index des conversations et fournit les lignes, l'aperçu et la recherche au menu. |
| `claude-hook` | Crochet de Claude Code (passé par `--settings`, seulement dans ces fenêtres) : écrit l'état, en garde une copie synchronisée sur le disque pour la réouverture, et envoie les notifications. Il n'affiche jamais rien, sinon Claude l'ajouterait à la conversation. |
| `claude-focus` | Met une fenêtre au premier plan par son pid (petit script KWin). |
| `claude-couleurs` | Génère pour chaque couleur la feuille de style Konsole, le thème Claude Code (`~/.claude/themes/`), les icônes, un `.desktop` caché et une règle KWin sans décoration. |
| `claude-titre` | Demande à Haiku un titre court et un sous-titre pour une conversation (une fois, en arrière-plan). |
| `claude-editeur` | Éditeur de Ctrl+G : ouvre Kate, et une image collée devient un fichier dans `~/claude/images/` que Claude peut lire. |

Quelques bizarreries de KDE gérées en route :

- fzf tourne dans son propre pseudo-terminal, sans les séquences de « mise à jour synchronisée » : sinon Konsole figeait parfois la fenêtre toute blanche ;
- c'est le lanceur qui écrit le titre de la fenêtre, pas Claude ;
- la barre des tâches de Plasma 6.8 range toute fenêtre dont l'exécutable s'appelle `konsole` sous Konsole, quel que soit son identifiant. `claude-window` lance donc une copie de Konsole nommée `claude-konsole` (dans `~/.cache/claude-launcher/`, recopiée quand Konsole est mis à jour), et chaque fenêtre retrouve son `.desktop` et son icône ;
- une fenêtre fermée à la main et une fenêtre fermée par une déconnexion reçoivent toutes les deux un simple SIGHUP. Le lanceur demande à ksmserver (`isShuttingDown`) et à systemd (`stopping`) lequel des deux c'était, et ne garde la fenêtre que dans le second cas ;
- Plasma ne ferme jamais une notification passée dans son historique, donc `notify-send -w` attendait des heures. Le crochet abandonne au bout de 2 minutes : la notification reste, son bouton « Afficher » ne fait simplement plus rien.

## Tests

```bash
cargo build --release && python3 tools/test-reprise.py
```

13 vérifications de la réouverture (plantage, déconnexion, fenêtre fermée à la main, conversation supprimée, fenêtre encore ouverte…) dans un dossier personnel jetable, avec un faux `claude`, un faux KDE et un faux Konsole. Quelques secondes.

## Désinstaller

```bash
./uninstall.sh
```

Tes conversations ne sont pas touchées. La réouverture automatique est retirée aussi.
