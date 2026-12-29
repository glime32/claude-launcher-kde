// Claude Code windows in the middle of the panel: one tile each, with Claude's state.
// They are hidden from the normal task list by a KWin rule; this widget reads the small
// file the Claude windows rewrite whenever something changes (claude-launcher, claude-hook).

import QtQuick
import QtCore
import QtQml
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import org.kde.plasma.extras as PlasmaExtras
import org.kde.taskmanager as TaskManager
import org.kde.kirigami as Kirigami

PlasmoidItem {
    id: root
    preferredRepresentation: fullRepresentation

    readonly property string stateDir: StandardPaths.writableLocation(StandardPaths.RuntimeLocation) + "/claude-couleurs/"
    readonly property string stateFile: stateDir + "fenetres.json"
    readonly property string focusTool: "/home/glime/.local/bin/claude-focus"
    property var windows: []
    property string lastText: ""
    // only what needs you stays in the panel, and the coordination, always first; every window
    // is in the menu of the dotted button
    // closed, the coordination keeps its place, faded: a click reopens the last one (CZ1a)
    readonly property var closedCoordination: ({
        couleur: "coordination", ferme: true, pid: "", etat: "", titre: "Coordination",
        icone: "/home/glime/.local/share/icons/claude-code-coordination-tuile.png"
    })
    readonly property var shown: (windows.some(w => w.couleur === "coordination")
                                  ? windows.filter(w => w.couleur === "coordination") : [closedCoordination])
        .concat(windows.filter(w => w.couleur !== "coordination"
                                    && (w.etat === "attente" || w.etat === "travail"
                                        || (w.etat === "fini" && (w.question || asking[w.couleur])))))
    // finished on a question: <color>.question, written by claude-hook (read here too, since an
    // older launcher rewrites fenetres.json without the « question » field)
    property var asking: ({})

    function readQuestions() {
        for (const w of windows) {
            if (w.etat !== "fini")
                continue
            const name = w.couleur
            const xhr = new XMLHttpRequest()
            xhr.onreadystatechange = () => {
                if (xhr.readyState !== XMLHttpRequest.DONE)
                    return
                const yes = xhr.responseText.trim() !== ""
                if (!!asking[name] !== yes) {
                    const a = Object.assign({}, asking)
                    a[name] = yes
                    asking = a
                }
            }
            xhr.open("GET", stateDir + name + ".question")
            xhr.send()
        }
    }

    // when each window last finished (pid → ms), to put first in the menu those that
    // finished since it was last opened
    property var lastStates: null
    property var finishedAt: ({})
    property real menuOpenedAt: 0

    function read() {
        const xhr = new XMLHttpRequest()
        xhr.onreadystatechange = () => {
            if (xhr.readyState !== XMLHttpRequest.DONE)
                return
            const text = xhr.status === 0 || xhr.status === 200 ? xhr.responseText : ""
            if (text === lastText)
                return
            lastText = text
            try {
                windows = text ? JSON.parse(text) : []
            } catch (e) {
                windows = []
            }
            noteFinished()
            readQuestions()
        }
        xhr.open("GET", stateFile)
        xhr.send()
    }

    function noteFinished() {
        const states = {}
        for (const w of windows) {
            if (lastStates && w.etat === "fini" && lastStates[w.pid] !== "fini")
                finishedAt[w.pid] = Date.now()
            states[w.pid] = w.etat
        }
        lastStates = states
    }

    // the coordination, then waiting for you, then finished since the menu was last opened, then
    // working, then the rest;
    // the panel's order inside each group
    function ordered() {
        const rank = w => w.couleur === "coordination" ? -1
                        : w.etat === "attente" ? 0
                        : w.etat === "fini" && (finishedAt[w.pid] || 0) > menuOpenedAt ? 1
                        : w.etat === "travail" ? 2
                        : w.etat === "fini" ? 3
                        : 4
        return windows.map((w, i) => ({ w: w, i: i }))
                      .sort((a, b) => rank(a.w) - rank(b.w) || a.i - b.i)
                      .map(x => x.w)
    }

    // the menu, in its order when it was opened, then what is typed while it is open:
    // windows whose title or color name holds it, accents and capitals aside
    property var opened: []
    property string query: ""
    readonly property var results: opened.filter(w => matches(w, query))
    onQueryChanged: listView.currentIndex = 0

    function openList(button) {
        if (list.visible) {
            list.visible = false
            return
        }
        list.visualParent = button
        query = ""
        opened = ordered()
        menuOpenedAt = Date.now()
        list.visible = true
        list.requestActivate()
        keys.forceActiveFocus()
    }

    function activate(i) {
        const w = results[i]
        if (!w)
            return
        list.visible = false
        run(w.pid)
    }

    function foldChar(c) {
        const f = c.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase()
        return f.length ? f : c
    }

    function folded(s) {
        return Array.from(String(s || "")).map(foldChar)
    }

    // where q starts among the characters, -1 if nowhere
    function findIn(chars, q) {
        for (let i = 0; i + q.length <= chars.length; i++) {
            let k = 0
            while (k < q.length && chars[i + k] === q[k])
                k++
            if (k === q.length)
                return i
        }
        return -1
    }

    function matches(w, text) {
        const q = folded(text.trim())
        return !q.length || findIn(folded(w.titre), q) >= 0 || findIn(folded(shortName(w)), q) >= 0
    }

    // the text with the part that matches in light violet and bold
    function marked(s, text) {
        const chars = Array.from(String(s || ""))
        const q = folded(text.trim())
        const i = q.length ? findIn(chars.map(foldChar), q) : -1
        if (i < 0)
            return escaped(s)
        return escaped(chars.slice(0, i).join("")) + "<font color=\"#d7a6f0\"><b>"
             + escaped(chars.slice(i, i + q.length).join("")) + "</b></font>" + escaped(chars.slice(i + q.length).join(""))
    }

    function shortName(w) {
        return String(w.couleur || "").replace(/^contour-/, "contour ")
    }

    function escaped(text) {
        return String(text || "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    }

    // « marron · a fini », « contour 1 · travaille »
    function nameLine(w) {
        const name = shortName(w)
        const state = w.etat === "travail" ? "travaille"
                    : w.etat === "attente" ? "attend ton accord"
                    : w.etat === "fini" ? "a fini"
                    : ""
        const colored = name ? "<font color=\"" + w.hex + "\">" + escaped(name) + "</font>" : ""
        return [colored, state].filter(s => s).join(" · ")
    }

    function stateMark(state) {
        return state === "travail" ? "⏳" : state === "attente" ? "!" : state === "fini" ? "✓" : ""
    }

    function stateColor(state) {
        return state === "travail" ? "#eab308" : state === "attente" ? "#ef4444" : "#22c55e"
    }

    Timer {
        interval: 3000
        repeat: true
        running: true
        triggeredOnStart: true
        onTriggered: root.read()
    }

    // claude-hook --attendre returns as soon as fenetres.json changes: a window that starts
    // waiting for you shows at once, the timer above is only a fallback
    P5Support.DataSource {
        id: watcher
        engine: "executable"
        property int round: 0
        property real since: 0
        function next() {
            round += 1
            since = Date.now()
            connectSource("/home/glime/.local/bin/claude-hook --attendre " + round)
        }
        onNewData: source => {
            disconnectSource(source)
            root.read()
            if (Date.now() - since < 1000)
                retry.start()
            else
                next()
        }
        Component.onCompleted: next()
    }

    Timer {
        id: retry
        interval: 5000
        onTriggered: watcher.next()
    }

    P5Support.DataSource {
        id: exec
        engine: "executable"
        onNewData: source => disconnectSource(source)
    }

    function run(args) {
        exec.connectSource(root.focusTool + " " + args)
    }

    TaskManager.VirtualDesktopInfo { id: desktops }

    // right click on a tile: the window it was opened for
    property var target: null

    function openMenu(tile, data) {
        target = data
        menu.visualParent = tile
        menu.openRelative()
    }

    PlasmaExtras.Menu {
        id: menu
        placement: Plasmoid.location === PlasmaCore.Types.TopEdge ? PlasmaExtras.Menu.BottomPosedLeftAlignedPopup
                 : Plasmoid.location === PlasmaCore.Types.LeftEdge ? PlasmaExtras.Menu.RightPosedTopAlignedPopup
                 : Plasmoid.location === PlasmaCore.Types.RightEdge ? PlasmaExtras.Menu.LeftPosedTopAlignedPopup
                 : PlasmaExtras.Menu.TopPosedLeftAlignedPopup

        PlasmaExtras.MenuItem {
            text: "Renommer la conversation…"
            icon: "edit-rename"
            enabled: !!root.target && root.target.session !== ""
            onClicked: root.run("--renommer " + root.target.pid)
        }
        PlasmaExtras.MenuItem {
            text: root.target && root.target.epingle ? "Désépingler du menu" : "Épingler dans le menu"
            icon: "pin"
            enabled: !!root.target && root.target.session !== ""
            onClicked: root.run("--epingler " + root.target.pid)
        }
        PlasmaExtras.MenuItem {
            id: desktopItem
            text: "Envoyer vers le bureau"
            icon: "virtual-desktops"
            visible: desktops.numberOfDesktops > 1

            readonly property PlasmaExtras.Menu desktopMenu: PlasmaExtras.Menu {
                id: desktopMenu
                visualParent: desktopItem.action
            }
            readonly property Instantiator desktopItems: Instantiator {
                model: desktops.numberOfDesktops
                delegate: PlasmaExtras.MenuItem {
                    required property int index
                    text: "Bureau " + (index + 1)
                    onClicked: root.run("--bureau " + root.target.pid + " " + (index + 1))
                }
                onObjectAdded: (index, object) => desktopMenu.addMenuItem(object, null)
                onObjectRemoved: (index, object) => desktopMenu.removeMenuItem(object)
            }
        }
        PlasmaExtras.MenuItem { separator: true }
        PlasmaExtras.MenuItem {
            text: "Ouvrir le dossier dans Dolphin"
            icon: "system-file-manager"
            onClicked: root.run("--dossier " + root.target.pid)
        }
        PlasmaExtras.MenuItem {
            text: "Nouvelle conversation dans le même dossier"
            icon: "list-add"
            onClicked: root.run("--nouvelle " + root.target.pid)
        }
    }

    // every Claude window: tile, color name in its color, title, state; typing searches
    PlasmaCore.Dialog {
        id: list
        type: PlasmaCore.Dialog.AppletPopup
        location: Plasmoid.location
        hideOnWindowDeactivate: true
        flags: Qt.WindowStaysOnTopHint

        mainItem: Item {
            id: panneau
            readonly property int row: Kirigami.Units.gridUnit * 2
            width: Kirigami.Units.gridUnit * 22
            height: typed.height + Math.max(row, Math.min(listView.count, 12) * row)

            Item {
                id: keys
                focus: true
                Keys.onPressed: event => {
                    if (event.key === Qt.Key_Escape) {
                        if (root.query)
                            root.query = ""
                        else
                            list.visible = false
                    } else if (event.key === Qt.Key_Down) {
                        listView.incrementCurrentIndex()
                    } else if (event.key === Qt.Key_Up) {
                        listView.decrementCurrentIndex()
                    } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                        root.activate(listView.currentIndex)
                    } else if (event.key === Qt.Key_Backspace) {
                        root.query = Array.from(root.query).slice(0, -1).join("")
                    } else if (event.text && event.text >= " "
                               && !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))) {
                        root.query += event.text
                    } else {
                        return
                    }
                    event.accepted = true
                }
            }

            // nothing until you type: then what you typed, small, at the top
            RowLayout {
                id: typed
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.leftMargin: 9
                visible: root.query !== ""
                height: visible ? Math.round(Kirigami.Units.gridUnit * 1.5) : 0
                spacing: 7

                // a small grey magnifier
                Item {
                    id: loupe
                    readonly property real trait: Math.max(1.5, width * 0.14)
                    Layout.preferredWidth: Math.round(Kirigami.Units.gridUnit * 0.8)
                    Layout.preferredHeight: Layout.preferredWidth

                    Rectangle {
                        width: loupe.width * 0.72
                        height: width
                        radius: width / 2
                        color: "transparent"
                        border.width: loupe.trait
                        border.color: Kirigami.Theme.disabledTextColor
                    }
                    Rectangle {
                        x: loupe.width * 0.6
                        y: loupe.height * 0.6
                        width: loupe.width * 0.45
                        height: loupe.trait
                        radius: height / 2
                        rotation: 45
                        transformOrigin: Item.Left
                        color: Kirigami.Theme.disabledTextColor
                    }
                }
                Text {
                    Layout.fillWidth: true
                    text: root.query
                    color: Kirigami.Theme.textColor
                    font.pointSize: Kirigami.Theme.smallFont.pointSize
                    elide: Text.ElideLeft
                }
            }

            Text {
                anchors.centerIn: listView
                visible: listView.count === 0
                text: root.query ? "Aucune fenêtre ne correspond" : "Aucune fenêtre Claude ouverte"
                color: Kirigami.Theme.disabledTextColor
            }

            ListView {
                id: listView
                anchors.top: typed.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: root.results

                delegate: Rectangle {
                    id: line
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    height: panneau.row
                    radius: 5
                    color: line.ListView.isCurrentItem ? Qt.rgba(1, 1, 1, 0.08) : "transparent"

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 7
                        anchors.rightMargin: 7
                        spacing: 9

                        Kirigami.Icon {
                            Layout.preferredWidth: Math.round(line.height * 0.78)
                            Layout.preferredHeight: Layout.preferredWidth
                            source: line.modelData.icone
                        }
                        Text {
                            Layout.preferredWidth: Kirigami.Units.gridUnit * 5
                            textFormat: Text.StyledText
                            text: root.marked(root.shortName(line.modelData), root.query)
                            color: line.modelData.hex
                            font.bold: true
                            elide: Text.ElideRight
                        }
                        Text {
                            Layout.fillWidth: true
                            textFormat: Text.StyledText
                            text: root.marked(line.modelData.titre, root.query)
                            color: Kirigami.Theme.textColor
                            elide: Text.ElideRight
                        }
                        Text {
                            Layout.preferredWidth: Kirigami.Units.gridUnit
                            horizontalAlignment: Text.AlignHCenter
                            text: ({ travail: "⏳", attente: "❗", fini: "✓" })[line.modelData.etat] || ""
                            color: Kirigami.Theme.textColor
                        }
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        onEntered: listView.currentIndex = line.index
                        onClicked: mouse => {
                            if (mouse.button === Qt.RightButton)
                                root.openMenu(line, line.modelData)
                            else
                                root.activate(line.index)
                        }
                    }
                }
            }
        }
    }

    fullRepresentation: RowLayout {
        spacing: Kirigami.Units.smallSpacing
        Layout.minimumWidth: implicitWidth
        Layout.preferredWidth: implicitWidth
        Layout.fillWidth: false

        // empty space on both sides of the group, no line
        Item { implicitWidth: root.windows.length ? Kirigami.Units.gridUnit : 0 }

        // four dots in a square: the menu of every Claude window
        Item {
            id: dots
            Layout.fillHeight: true
            Layout.preferredWidth: height

            Rectangle {
                anchors.fill: parent
                anchors.margins: Math.round(parent.height * 0.12)
                radius: Math.round(width * 0.2)
                color: dotsArea.containsMouse || list.visible ? Qt.rgba(1, 1, 1, 0.12) : "transparent"
            }
            Grid {
                anchors.centerIn: parent
                columns: 2
                spacing: Math.round(dots.height * 0.16)
                Repeater {
                    model: 4
                    Rectangle {
                        width: Math.max(3, Math.round(dots.height * 0.15))
                        height: width
                        radius: width / 2
                        color: Kirigami.Theme.textColor
                    }
                }
            }
            PlasmaCore.ToolTipArea {
                anchors.fill: parent
                mainText: "Toutes les fenêtres Claude"
                subText: root.windows.length + " ouvertes"
                active: !list.visible
            }
            MouseArea {
                id: dotsArea
                anchors.fill: parent
                hoverEnabled: true
                onClicked: root.openList(dots)
            }
        }

        Repeater {
            model: root.shown

            Item {
                id: tile
                required property var modelData
                Layout.fillHeight: true
                Layout.preferredWidth: height

                Kirigami.Icon {
                    anchors.fill: parent
                    anchors.margins: Math.round(tile.height * 0.12)
                    source: tile.modelData.icone
                    opacity: tile.modelData.ferme ? 0.4 : 1
                }

                // state: a colored badge with its sign, in the corner
                Rectangle {
                    visible: mark.text !== ""
                    width: Math.round(tile.height * 0.5)
                    height: width
                    radius: width / 2
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    color: root.stateColor(tile.modelData.etat)
                    border.color: "black"
                    border.width: Math.max(1, Math.round(width / 14))

                    Text {
                        id: mark
                        anchors.centerIn: parent
                        text: root.stateMark(tile.modelData.etat)
                        font.pixelSize: Math.round(parent.width * 0.62)
                        font.bold: true
                        color: "white"
                    }
                }

                // checked with the box at the right of the window's bar
                Rectangle {
                    visible: !!tile.modelData.coche
                    width: Math.round(tile.height * 0.42)
                    height: width
                    radius: Math.round(width * 0.22)
                    anchors.right: parent.right
                    anchors.top: parent.top
                    color: "black"
                    border.color: "#3A3A3E"
                    border.width: Math.max(1, Math.round(width / 9))

                    Text {
                        anchors.centerIn: parent
                        text: "✓"
                        font.pixelSize: Math.round(parent.width * 0.78)
                        font.bold: true
                        color: "#3A3A3E"
                    }
                }

                // the title, then the window's color name written in its color and its state
                PlasmaCore.ToolTipArea {
                    id: tip
                    anchors.fill: parent
                    textFormat: Text.StyledText
                    mainText: root.escaped(tile.modelData.titre)
                    subText: tile.modelData.ferme ? "Fermée · un clic rouvre la dernière" : root.nameLine(tile.modelData)
                }

                MouseArea {
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    // the title right away, without the usual tooltip delay
                    onEntered: tip.showToolTip()
                    onExited: tip.hideImmediately()
                    onClicked: mouse => {
                        if (tile.modelData.ferme) {
                            tip.hideImmediately()
                            exec.connectSource("/home/glime/.local/bin/claude-window --coordination")
                        } else if (mouse.button === Qt.RightButton) {
                            tip.hideImmediately()
                            root.openMenu(tile, tile.modelData)
                        } else {
                            root.run(tile.modelData.pid)
                        }
                    }
                }
            }
        }

        Item { implicitWidth: root.windows.length ? Kirigami.Units.gridUnit : 0 }
    }
}
