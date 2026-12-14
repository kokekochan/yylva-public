import QtQuick

// Never dereference a path, even if an installed runtime file exists.
QtObject {
    readonly property bool inMemory: true
    property string path
    property bool atomicWrites
    property bool watchChanges
    property bool printErrors
    property string value
    signal loaded()
    signal loadFailed()
    signal fileChanged()
    function text() { return value }
    function setText(data) { value = data }
    function reload() {
        if (value) loaded()
        else loadFailed()
    }
}
