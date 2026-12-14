import QtQuick

Loader {
    property var bar
    property string text
    property string tooltipText
    property color activeColor
    property int iconSize: 24
    property Component iconComponent
    signal pressed(int code)
    sourceComponent: iconComponent
}
