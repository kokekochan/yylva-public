pragma Singleton
import QtQuick

QtObject {
    property real scale: 1
    property int cornerRadius: 0
    property var font: ({
        family: "monospace", body: 14, bodySmall: 13, caption: 12, subtitle: 15,
        display: 20, heading: 16, iconSmall: 12, icon: 16
    })
    property var spacing: ({ hairline: 1, controlHeight: 32 })
    function duration(ms) { return 0 }
    function space(n) { return Math.round(n * scale) }
    function controlFill(hover, selected, fg, accent) { return Qt.color("#191b1c") }
    function hoverFillFor(fg, accent) { return Qt.color("#212a26") }
    function selectedFillFor(fg, accent) { return Qt.color("#38423e") }
    function selectedStateColor(fg, accent) { return Qt.color("#1a3b27") }
}
