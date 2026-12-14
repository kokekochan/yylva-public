pragma Singleton
import QtQuick
QtObject {
    property real scale: 1
    function space(value) { return Math.round(value * scale) }
}
