import QtQuick
Loader {
    objectName: "button"
    property Component iconComponent
    property int iconSize: 24
    property color activeColor: "#ff0000"
    property var bar
    property string tooltipText
    signal pressed(int code)
    sourceComponent: iconComponent
}
