pragma Singleton
import QtQuick

QtObject {
    property color accent: "#cb1823"
    property color background: "#111314"
    property color foreground: "#e5ece8"
    property color urgent: "#dcffe4"
    property color warning: "#bdedc8"
    property var popups: ({ background: background })
}
