import QtQuick

Item {
    id: panel
    property string moduleName
    property string ipcTarget
    property bool manageIpc
    property bool opened
    property var bar: null
    property var settings: ({})
    property QtObject controller: QtObject {
        function show() { panel.opened = true }
        function hide() { panel.opened = false }
    }
    function open() { controller.show() }
    function close() { controller.hide() }
    function toggle() { if (opened) close(); else open() }
    objectName: moduleName
}
