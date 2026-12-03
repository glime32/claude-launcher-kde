// The virtual desktops, drawn like KDE's pager, with the number of Claude windows of each
// in a violet badge. KDE's pager can't count them, and a widget can't see them either (they
// are kept off the task bar): the KWin script claude-bureaux sends their places here.

import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import org.kde.taskmanager as TaskManager
import org.kde.kirigami as Kirigami
import org.kde.ksvg as KSvg

PlasmoidItem {
    id: root
    preferredRepresentation: fullRepresentation

    TaskManager.VirtualDesktopInfo { id: desktops }

    // { l, h: screen size, b: { desktop id: { n: Claude windows, f: [[x, y, w, h, active]…] } } }
    readonly property var etat: {
        try {
            return JSON.parse(Plasmoid.configuration.etat)
        } catch (e) {
            return { l: 16, h: 10, b: {} }
        }
    }

    P5Support.DataSource {
        id: exec
        engine: "executable"
        onNewData: source => disconnectSource(source)
    }

    function go(id) {
        if (id && id !== desktops.currentDesktop)
            exec.connectSource("busctl --user set-property org.kde.KWin /VirtualDesktopManager org.kde.KWin.VirtualDesktopManager current s " + id)
    }

    function step(by) {
        const ids = desktops.desktopIds
        const i = ids.indexOf(desktops.currentDesktop)
        const j = i + by
        if (i >= 0 && j >= 0 && j < ids.length)
            go(ids[j])
    }

    fullRepresentation: MouseArea {
        id: area
        readonly property real cellH: height
        readonly property real cellW: Math.round(cellH * root.etat.l / root.etat.h)
        readonly property int gap: 1
        Layout.fillHeight: true
        Layout.minimumWidth: row.implicitWidth
        Layout.preferredWidth: row.implicitWidth
        Layout.maximumWidth: row.implicitWidth
        acceptedButtons: Qt.NoButton
        onWheel: wheel => root.step(wheel.angleDelta.y < 0 || wheel.angleDelta.x < 0 ? 1 : -1)

        Row {
            id: row
            anchors.verticalCenter: parent.verticalCenter
            spacing: area.gap

            Repeater {
                model: desktops.desktopIds

                Item {
                    id: cell
                    required property var modelData
                    required property int index
                    readonly property var d: root.etat.b[modelData] || { n: 0, f: [] }
                    readonly property bool current: modelData === desktops.currentDesktop
                    width: area.cellW
                    height: area.cellH

                    KSvg.FrameSvgItem {
                        anchors.fill: parent
                        imagePath: "widgets/pager"
                        prefix: cell.current ? "active" : mouse.containsMouse ? "hover" : "normal"
                    }

                    Item {
                        anchors.fill: parent
                        clip: true
                        Repeater {
                            model: cell.d.f
                            Rectangle {
                                required property var modelData
                                readonly property real k: cell.width / root.etat.l
                                x: Math.round(modelData[0] * k)
                                y: Math.round(modelData[1] * cell.height / root.etat.h)
                                width: Math.max(2, Math.round(modelData[2] * k))
                                height: Math.max(2, Math.round(modelData[3] * cell.height / root.etat.h))
                                color: Qt.alpha(Kirigami.Theme.textColor, modelData[4] ? 0.3 : 0.17)
                                border.width: 1
                                border.color: Qt.alpha(Kirigami.Theme.textColor, modelData[4] ? 0.8 : 0.5)
                            }
                        }
                    }

                    Rectangle {
                        visible: cell.d.n > 0
                        width: Math.round(cell.height * 0.55)
                        height: width
                        radius: width / 2
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.rightMargin: -1
                        anchors.topMargin: -1
                        color: "#61008a"
                        border.color: "black"
                        border.width: Math.max(1, Math.round(width / 14))

                        Text {
                            anchors.centerIn: parent
                            text: cell.d.n
                            font.pixelSize: Math.round(parent.width * 0.62)
                            font.bold: true
                            color: "white"
                        }
                    }

                    PlasmaCore.ToolTipArea {
                        anchors.fill: parent
                        mainText: desktops.desktopNames[cell.index] || ""
                        subText: cell.d.n === 0 ? "aucune fenêtre Claude"
                               : cell.d.n === 1 ? "1 fenêtre Claude" : cell.d.n + " fenêtres Claude"
                    }

                    MouseArea {
                        id: mouse
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: root.go(cell.modelData)
                    }
                }
            }
        }
    }
}
