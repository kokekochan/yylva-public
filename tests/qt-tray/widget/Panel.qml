import QtQuick

// Stand in for the shell panel so a tray test never discovers a real daemon.
Item {
    objectName: "stubPanel"
    property var tokens: ({ accent: "#5eea8c" })
    property int launches: 0
    property int resets: 0
    function openYylvaTerminal() { launches++ }
    function resetChat() { resets++ }
    function toggle() { if (opened) close(); else open() }
    property bool opened: false
    property bool busy: false
    property bool agentsOpen: false
    property bool popoutSwitchClosing: false

    function open() {
        opened = true
        busy = true
    }

    function close() {
        opened = false
        busy = false
    }
}
