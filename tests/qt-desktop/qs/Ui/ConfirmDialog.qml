import QtQuick

Item {
    property bool opened
    property int selectedIndex
    property string confirmText
    property string message
    property string fontFamily
    property color foreground
    property color background
    signal confirmed()
    signal canceled()
    function handleKey(event) {}
    visible: opened
}
