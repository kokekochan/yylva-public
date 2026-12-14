import QtQuick

// Process state exists only in QML. No shell, clipboard, service or network.
QtObject {
    readonly property bool inMemory: true
    property bool stdinEnabled
    property bool running
    property var command
    property var stdout
    property var stderr
    signal started()
    signal exited(int exitCode)
    signal written(string line)
    function write(text) { written(text) }
}
